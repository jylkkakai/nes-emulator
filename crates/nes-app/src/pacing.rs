//! Running at the speed of a real console.

use std::time::{Duration, Instant};

/// Pictures per second: a picture takes 341 x 262 dots, minus half a dot on average, at three
/// dots per CPU cycle.
const CPU_HZ: f64 = 1_789_772.727;
const FRAME_SECONDS: f64 = (341.0 * 262.0 - 0.5) / 3.0 / CPU_HZ;

/// Further behind than this, for example after the computer slept, don't race to catch up.
const MAX_DELAY: Duration = Duration::from_millis(200);

pub struct Pacing {
    next: Instant,
}

impl Pacing {
    pub fn new() -> Self {
        Pacing {
            next: Instant::now(),
        }
    }

    pub fn frame_time() -> Duration {
        Duration::from_secs_f64(FRAME_SECONDS)
    }

    /// Waits until the next picture is due.
    pub fn wait(&mut self) {
        let now = Instant::now();
        std::thread::sleep(self.advance(now));
    }

    /// Returns how long to wait.
    fn advance(&mut self, now: Instant) -> Duration {
        self.next += Self::frame_time();
        if now > self.next + MAX_DELAY {
            self.next = now;
        }
        self.next.saturating_duration_since(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_is_60_point_1_pictures_per_second() {
        let rate = 1.0 / Pacing::frame_time().as_secs_f64();
        assert!((60.09..60.11).contains(&rate), "{rate}");
    }

    #[test]
    fn short_delays_are_made_up_and_long_ones_are_not() {
        let start = Instant::now();
        let mut pacing = Pacing { next: start };
        let frame = Pacing::frame_time();
        assert_eq!(pacing.advance(start), frame);
        // This picture took two and a half, so the next ones follow without a wait.
        assert_eq!(pacing.advance(start + frame * 7 / 2), Duration::ZERO);
        assert_eq!(pacing.advance(start + frame * 7 / 2), Duration::ZERO);
        assert!(pacing.advance(start + frame * 7 / 2) > Duration::ZERO);
        let late = start + Duration::from_secs(5);
        assert_eq!(pacing.advance(late), Duration::ZERO);
        assert_eq!(pacing.advance(late), frame);
    }
}
