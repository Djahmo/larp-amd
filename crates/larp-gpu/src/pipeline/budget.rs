//! An elapsed-time window shared by recording threads of one frame.
//!
//! An exclusive reservation can refuse a second recording thread while
//! the first still has almost all its allowance left. The optional deadline
//! policy lets both wait concurrently until the same window expires. This
//! bounds elapsed waiting, not the sum of overlapping waits. The default
//! reservation policy remains in `make::run_with_frame_budget`.

use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) struct Wait {
    began: Instant,
    budget: Duration,
}

impl Wait {
    pub(super) fn new(began: Instant, budget: Duration) -> Self {
        Self { began, budget }
    }

    /// Keep the grant's start when entering a wait later or waking again.
    pub(super) fn remaining(self, now: Instant) -> Duration {
        self.budget.saturating_sub(now.saturating_duration_since(self.began))
    }
}

pub(super) struct FrameDeadline {
    frame: Option<u64>,
    window: Option<Wait>,
}

impl FrameDeadline {
    pub(super) const fn new() -> Self {
        Self { frame: None, window: None }
    }

    /// Called under one mutex, with `now` read while that mutex is held.
    /// Only a newer frame can replace the window; old requests cannot
    /// move its frame number backwards or reopen an exhausted allowance.
    pub(super) fn request(&mut self, frame: u64, budget: Duration, now: Instant) -> Option<Wait> {
        if self.frame.is_some_and(|current| frame < current) {
            return None;
        }
        if self.frame != Some(frame) {
            self.frame = Some(frame);
            self.window = None;
        }
        if budget.is_zero() {
            return None;
        }
        let window = *self.window.get_or_insert(Wait::new(now, budget));
        (!window.remaining(now).is_zero()).then_some(window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simultaneous_recorders_receive_the_same_window() {
        let shared = std::sync::Mutex::new(FrameDeadline::new());
        let barrier = std::sync::Barrier::new(2);
        let now = Instant::now();
        let budget = Duration::from_millis(8);
        std::thread::scope(|scope| {
            let recorders: Vec<_> = (0..2).map(|_| scope.spawn(|| {
                barrier.wait();
                shared.lock().unwrap().request(11, budget, now)
            })).collect();
            for recorder in recorders {
                assert_eq!(recorder.join().unwrap().unwrap().remaining(now), budget);
            }
        });
    }

    #[test]
    fn later_requests_share_the_first_requests_remaining_time() {
        let mut deadline = FrameDeadline::new();
        let now = Instant::now();
        let budget = Duration::from_millis(8);
        let first = deadline.request(11, budget, now).unwrap();
        let later = now + Duration::from_millis(3);
        let second = deadline.request(11, budget, later).unwrap();
        assert_eq!(first.remaining(later), Duration::from_millis(5));
        assert_eq!(second.remaining(later), first.remaining(later));
    }

    #[test]
    fn expired_frames_cannot_start_another_window() {
        let mut deadline = FrameDeadline::new();
        let now = Instant::now();
        let budget = Duration::from_millis(8);
        assert!(deadline.request(11, budget, now).is_some());
        assert!(deadline.request(11, budget, now + budget).is_none());
        assert!(deadline.request(11, budget, now + budget * 2).is_none());
    }

    #[test]
    fn a_stale_frame_cannot_reopen_or_replace_the_new_frames_window() {
        let mut deadline = FrameDeadline::new();
        let now = Instant::now();
        let budget = Duration::from_millis(8);
        assert!(deadline.request(11, budget, now).is_some());
        assert!(deadline.request(12, budget, now + budget).is_some());
        assert!(deadline.request(11, budget, now + budget).is_none());
        assert!(deadline.request(12, budget, now + budget * 2).is_none());
        assert_eq!(deadline.request(13, budget, now + budget * 2).unwrap()
            .remaining(now + budget * 2), budget);
    }

    #[test]
    fn time_between_grant_and_wait_does_not_restart_the_allowance() {
        let mut deadline = FrameDeadline::new();
        let now = Instant::now();
        let budget = Duration::from_millis(8);
        let granted = deadline.request(11, budget, now).unwrap();
        assert_eq!(granted.remaining(now + Duration::from_millis(7)), Duration::from_millis(1));
        assert_eq!(granted.remaining(now + budget), Duration::ZERO);
        assert_eq!(granted.remaining(now + budget * 2), Duration::ZERO);
    }

    #[test]
    fn a_zero_budget_retires_stale_frames_without_starting_a_window() {
        let mut deadline = FrameDeadline::new();
        let now = Instant::now();
        let budget = Duration::from_millis(8);
        assert!(deadline.request(12, Duration::ZERO, now).is_none());
        assert!(deadline.request(11, budget, now).is_none());
        assert_eq!(deadline.request(12, budget, now + budget).unwrap().remaining(now + budget), budget);
    }

    #[test]
    fn another_allowance_cannot_change_an_existing_windows_deadline() {
        let mut deadline = FrameDeadline::new();
        let now = Instant::now();
        let budget = Duration::from_millis(8);
        deadline.request(11, budget, now).unwrap();
        let later = now + Duration::from_millis(7);
        assert_eq!(deadline.request(11, budget * 100, later).unwrap().remaining(later), Duration::from_millis(1));
        assert!(deadline.request(11, budget * 100, now + budget).is_none());
    }
}
