//! How long the live map's frames take on its thread (§1066):
//! each frame drawn timed, and summed up every few seconds of drawing
//! for a log line, so a slow machine's numbers can be read off its log.

use std::time::{Duration, Instant};

/// Frames timed before a summary, at the least.
const FRAMES: usize = 60;

/// Drawing time between summaries, at the least.
const EVERY: Duration = Duration::from_secs(5);

/// The frames timed since the last summary.
#[derive(Debug, Default)]
pub struct Timing {
    took: Vec<Duration>,
    since: Option<Instant>,
}

/// A frame slower than this misses a 60 Hz display's refresh.
pub const SLOW: Duration = Duration::from_millis(16);

/// A summary of frames' times: how many, the middle one, the one
/// slower than 95 in 100, the slowest, and how many were too slow for
/// a 60 Hz display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub frames: usize,
    pub median: Duration,
    pub p95: Duration,
    pub max: Duration,
    pub slow: usize,
}

impl std::fmt::Display for Summary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        write!(
            f,
            "{} frames, median {:.1} ms, p95 {:.1} ms, max {:.1} ms, {} over 16 ms",
            self.frames,
            ms(self.median),
            ms(self.p95),
            ms(self.max),
            self.slow
        )
    }
}

impl Timing {
    /// A frame that took `took`.
    pub fn add(&mut self, took: Duration) {
        self.since.get_or_insert_with(Instant::now);
        self.took.push(took);
    }

    /// The frames timed, summed up and let go of, once there are enough
    /// of them over long enough.
    pub fn summary(&mut self) -> Option<Summary> {
        let since = self.since?;
        if self.took.len() < FRAMES || since.elapsed() < EVERY {
            return None;
        }
        let summary = summarize(&mut self.took);
        self.took.clear();
        self.since = None;
        summary
    }
}

fn summarize(took: &mut [Duration]) -> Option<Summary> {
    took.sort_unstable();
    let at = |q: f64| took[((took.len() - 1) as f64 * q).round() as usize];
    Some(Summary {
        frames: took.len(),
        median: at(0.5),
        p95: at(0.95),
        max: *took.last()?,
        slow: took.iter().filter(|t| **t > SLOW).count(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summary_reads_the_middle_the_slow_and_the_slowest() {
        let mut took: Vec<Duration> = (1..=100).map(Duration::from_millis).collect();
        let s = summarize(&mut took).unwrap();
        assert_eq!(s.frames, 100);
        assert_eq!(s.median, Duration::from_millis(51));
        assert_eq!(s.p95, Duration::from_millis(95));
        assert_eq!(s.max, Duration::from_millis(100));
        assert_eq!(s.slow, 84);
        assert!(Timing::default().summary().is_none());
    }
}
