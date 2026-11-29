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
        present(frame)?;
        self.pacer.record_submit(now);
        if frame == AnimationFrame::Final {
            self.active = None;
        }
        Ok(true)
    }
}
