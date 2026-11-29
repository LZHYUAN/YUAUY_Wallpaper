//! Pure animation calculations and elapsed-time frame requests.

pub mod legacy_math;
pub mod startup;

use std::time::Duration;

use crate::pacing::{FramePacer, PacingError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationFrame {
    Active {
        elapsed: Duration,
    },
    /// Present the completed static composition.
    Final,
}

#[derive(Debug, Clone, Copy)]
struct ActiveAnimation {
    started_at: Duration,
    duration: Duration,
}

/// On-demand timeline for one output. Times share one caller-supplied monotonic
/// epoch and wakeups come from the event loop. Retain across cap/refresh changes.
#[derive(Debug)]
pub struct AnimationTimeline {
    pacer: FramePacer,
    active: Option<ActiveAnimation>,
}

impl AnimationTimeline {
    pub fn new(refresh_hz: f64, max_fps: u32) -> Result<Self, PacingError> {
        Ok(Self {
            pacer: FramePacer::new(refresh_hz, max_fps)?,
            active: None,
        })
    }

    pub fn reconfigure(&mut self, refresh_hz: f64, max_fps: u32) -> Result<(), PacingError> {
        self.pacer.reconfigure(refresh_hz, max_fps)
    }

    pub fn target_fps(&self) -> f64 {
        self.pacer.target_fps()
    }

    /// The caller supplies the animation's logical start. An active animation
    /// must complete before this timeline accepts another.
    pub fn start(&mut self, started_at: Duration, duration: Duration) -> bool {
        if self.active.is_some() {
            return false;
        }
        self.active = Some(ActiveAnimation {
            started_at,
            duration,
        });
        true
    }

    pub(crate) fn record_static_submit(&mut self, now: Duration) {
        self.pacer.record_submit(now);
    }

    pub fn next_deadline(&self) -> Option<Duration> {
        let active = self.active?;
        Some(
            self.pacer
                .next_deadline()
                .unwrap_or(active.started_at)
                .max(active.started_at),
        )
    }

    /// Invoke the presentation callback only on an eligible frame. A successful
    /// final frame clears the timeline. The owner handles error recovery before
    /// retrying, so a failed presentation never commits the animation.
    pub fn present_if_due<E>(
        &mut self,
        now: Duration,
        present: impl FnOnce(AnimationFrame) -> Result<(), E>,
    ) -> Result<bool, E> {
        self.present_if_due_with_completion(now, |frame| present(frame).map(|()| now))
    }

    /// A synchronous native submission may block. Use the completion time
    /// for the next deadline while sampling animation progress at frame start.
    pub(crate) fn present_if_due_with_completion<E>(
        &mut self,
        now: Duration,
        present: impl FnOnce(AnimationFrame) -> Result<Duration, E>,
    ) -> Result<bool, E> {
        let Some(active) = self.active else {
            return Ok(false);
        };
        if now < active.started_at || !self.pacer.ready(now) {
            return Ok(false);
        }
        let elapsed = now - active.started_at;
        let frame = if elapsed >= active.duration {
            AnimationFrame::Final
        } else {
            AnimationFrame::Active { elapsed }
        };
        let submitted_at = present(frame)?;
        self.pacer.record_submit(submitted_at);
        if frame == AnimationFrame::Final {
            self.active = None;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocking_submission_sets_the_next_deadline_without_changing_progress() {
        let mut timeline = AnimationTimeline::new(60.0, 25).unwrap();
        timeline.start(Duration::ZERO, Duration::from_secs(1));
        let started = Duration::from_millis(20);
        let completed = Duration::from_millis(65);
        timeline
            .present_if_due_with_completion(started, |frame| {
                assert_eq!(frame, AnimationFrame::Active { elapsed: started });
                Ok::<_, ()>(completed)
            })
            .unwrap();
        assert_eq!(timeline.next_deadline(), Some(Duration::from_millis(105)));
    }
}
