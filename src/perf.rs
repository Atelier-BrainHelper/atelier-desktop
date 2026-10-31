//! Performance measurements printed in the terminal, to compare with the
//! budget of `architecture/desktop-interface.md` (docs repository).
//!
//! Off by default. `--timings` (or `--stress`) turns them on, and each
//! measurement is printed as one line:
//!
//! ```text
//! [timing] page opened: 12.4 ms
//! ```
//!
//! Durations that end "on the next frame" are measured until GPUI starts
//! the frame after the one that shows the change: what the user waits for.
//!
//! `--scroll-test` scrolls the open page by itself, one step per frame, and
//! prints how regular the frames were ([`FrameIntervals`]).

use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// When the program started, for the startup time.
static PROCESS_START: OnceLock<Instant> = OnceLock::new();

/// Whether measurements are printed (read once from the arguments).
static TIMINGS_ENABLED: OnceLock<bool> = OnceLock::new();

/// Records the start of the program and reads the arguments. Called first
/// thing in `main`.
pub fn start() {
    PROCESS_START.get_or_init(Instant::now);
    TIMINGS_ENABLED
        .get_or_init(|| std::env::args().any(|arg| arg == "--timings" || arg == "--stress"));
}

/// Whether measurements are printed.
pub fn enabled() -> bool {
    TIMINGS_ENABLED.get().copied().unwrap_or(false)
}

/// When the program started (or now, if [`start`] was never called).
pub fn process_start() -> Instant {
    *PROCESS_START.get_or_init(Instant::now)
}

/// Prints one measurement, if measurements are enabled.
pub fn report(measured: &str, duration: Duration) {
    if enabled() {
        eprintln!(
            "[timing] {measured}: {:.1} ms",
            duration.as_secs_f64() * 1000.
        );
    }
}

/// The time between consecutive frames during an animation or a scroll.
///
/// When every frame is ready in time, the interval is the screen's refresh
/// interval (16.7 ms at 60 Hz, 8.3 ms at 120 Hz, 6.1 ms at 165 Hz). A frame
/// that took more than one and a half refreshes is "late": the eye sees a
/// stutter.
#[derive(Debug, Default)]
pub struct FrameIntervals {
    last_frame: Option<Instant>,
    intervals: Vec<Duration>,
}

impl FrameIntervals {
    /// Records that a frame starts now.
    pub fn record_frame(&mut self) {
        let now = Instant::now();
        if let Some(last_frame) = self.last_frame {
            self.intervals.push(now - last_frame);
        }
        self.last_frame = Some(now);
    }

    /// A one-line summary: the screen's refresh rate (estimated from the
    /// median interval), the average and worst intervals, and late frames.
    pub fn summary(&self) -> String {
        if self.intervals.is_empty() {
            return "no frames".to_string();
        }
        let mut milliseconds: Vec<f64> = self
            .intervals
            .iter()
            .map(|interval| interval.as_secs_f64() * 1000.)
            .collect();
        milliseconds.sort_by(f64::total_cmp);
        let refresh = milliseconds[milliseconds.len() / 2];
        let average = milliseconds.iter().sum::<f64>() / milliseconds.len() as f64;
        let worst = milliseconds.last().copied().unwrap_or_default();
        let late_frames: Vec<String> = self
            .intervals
            .iter()
            .enumerate()
            .filter(|(_, interval)| interval.as_secs_f64() * 1000. > refresh * 1.5)
            .map(|(frame_number, interval)| {
                format!("#{frame_number} {:.0} ms", interval.as_secs_f64() * 1000.)
            })
            .collect();
        // The first few late frames are enough to see where it happened.
        const LATE_FRAMES_SHOWN: usize = 5;
        let late_details = match late_frames.len() {
            0 => String::new(),
            count if count <= LATE_FRAMES_SHOWN => format!(" ({})", late_frames.join(", ")),
            count => format!(
                " ({}, and {} more)",
                late_frames[..LATE_FRAMES_SHOWN].join(", "),
                count - LATE_FRAMES_SHOWN
            ),
        };
        format!(
            "{} frames at about {:.0} Hz: average {average:.1} ms, worst {worst:.1} ms, {} late{late_details}",
            milliseconds.len(),
            1000. / refresh,
            late_frames.len(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regular_frames_are_never_late() {
        let frames = FrameIntervals {
            last_frame: None,
            intervals: vec![Duration::from_micros(16_667); 10],
        };
        assert!(frames.summary().ends_with("0 late"), "{}", frames.summary());
    }

    #[test]
    fn a_frame_twice_as_long_is_late() {
        let mut intervals = vec![Duration::from_micros(8_333); 9];
        intervals.push(Duration::from_micros(16_667));
        let frames = FrameIntervals {
            last_frame: None,
            intervals,
        };
        assert!(frames.summary().contains("120 Hz"), "{}", frames.summary());
        assert!(
            frames.summary().contains("1 late (#9 17 ms)"),
            "{}",
            frames.summary()
        );
    }
}
