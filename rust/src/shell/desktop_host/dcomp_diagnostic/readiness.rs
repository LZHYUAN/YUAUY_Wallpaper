//! Readiness state for the bounded existing-WorkerW lifecycle diagnostic.

use crate::desktop_host_gate::HostTopology;
use std::time::{Duration, Instant};

const FIRST_DELAY: Duration = Duration::from_millis(50);
const MAX_DELAY: Duration = Duration::from_millis(400);

#[derive(Default)]
pub(super) struct Retry {
    attempt: Option<(Instant, Duration)>,
}

impl Retry {
    pub(super) fn arm(&mut self, now: Instant) {
        self.attempt.get_or_insert((now + FIRST_DELAY, FIRST_DELAY));
    }

    pub(super) fn clear(&mut self) {
        self.attempt = None;
    }

    pub(super) fn wake_before(&self, deadline: Instant) -> Option<Instant> {
        self.attempt.map(|(at, _)| at).filter(|&at| at < deadline)
    }

    pub(super) fn take_due(&mut self, now: Instant, deadline: Instant) -> bool {
        let Some((at, delay)) = self.attempt else {
            return false;
        };
        if !(at..deadline).contains(&now) {
            return false;
        }
        let delay = (delay * 2).min(MAX_DELAY);
        self.attempt = Some((now + delay, delay));
        true
    }
}

#[derive(Default)]
pub(super) struct InvalidatedTopologies(Vec<HostTopology>);

impl InvalidatedTopologies {
    pub(super) fn record(&mut self, topology: HostTopology) {
        if self.allows(topology) {
            self.0.push(topology);
        }
    }

    pub(super) fn allows(&self, topology: HostTopology) -> bool {
        !self.0.contains(&topology)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readiness_backoff_starts_on_demand_caps_and_stops_at_deadline() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let deadline = at(1150);
        let mut retry = Retry::default();
        assert_eq!(retry.wake_before(deadline), None);
        assert!(!retry.take_due(start, deadline));

        retry.arm(start);
        for ms in [50, 150, 350, 750] {
            assert_eq!(retry.wake_before(deadline), Some(at(ms)));
            assert!(!retry.take_due(at(ms - 1), deadline));
            assert!(retry.take_due(at(ms), deadline));
            assert!(!retry.take_due(at(ms), deadline));
        }
        assert_eq!(retry.wake_before(deadline), None);
        assert!(!retry.take_due(deadline, deadline));
        assert!(!retry.take_due(at(1151), deadline));
    }

    #[test]
    fn repeated_events_preserve_backoff_and_a_new_wait_starts_fresh() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let deadline = at(1000);
        let mut retry = Retry::default();
        retry.arm(start);
        retry.arm(at(25));
        // A late wake can issue one Tick and schedules from the actual wake.
        assert!(retry.take_due(at(80), deadline));
        retry.arm(at(100));
        assert_eq!(retry.wake_before(deadline), Some(at(180)));
        retry.clear();
        assert_eq!(retry.wake_before(deadline), None);
        assert!(!retry.take_due(at(180), deadline));
        retry.arm(at(200));
        assert_eq!(retry.wake_before(deadline), Some(at(250)));
    }

    #[test]
    fn rediscovery_requires_fresh_identity_after_each_observed_loss() {
        let old = HostTopology {
            explorer_pid: 1,
            shell: 10,
            progman: 10,
            defview: 11,
            workerw: 12,
        };
        let replacement = HostTopology {
            explorer_pid: 2,
            ..old
        };
        let fresh_worker = HostTopology {
            workerw: 13,
            ..replacement
        };
        let mut invalidated = InvalidatedTopologies::default();
        assert!(invalidated.allows(old)); // A command alone does not prove loss.
        invalidated.record(old);
        assert!(!invalidated.allows(old));
        assert!(invalidated.allows(replacement));
        invalidated.record(replacement);
        assert!(!invalidated.allows(old));
        assert!(!invalidated.allows(replacement));
        assert!(invalidated.allows(fresh_worker));
    }
}
