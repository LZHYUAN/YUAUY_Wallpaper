//! Monotonic frame submission limiter, separate from animation equations.
//!
//! VSync remains the DXGI Present(sync_interval=1) mechanism on Windows. This
//! limiter supplies an additional software deadline for high-refresh monitors
//! (e.g. 144 Hz output with max_fps=120). It does NOT perform GPU Present.
use std::{num::NonZeroU32, time::Duration};

pub const DEFAULT_MAX_FPS: u32 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacingError {
    InvalidRefreshRate,
    InvalidFpsCap,
}

#[derive(Debug, Clone)]
pub struct FramePacer {
    refresh_hz: f64,
    target_fps: f64,
    minimum_interval: Duration,
    last_submit_at: Option<Duration>,
}

impl FramePacer {
    pub fn new(refresh_hz: f64, max_fps: u32) -> Result<Self, PacingError> {
        if !refresh_hz.is_finite() || refresh_hz <= 0.0 {
            return Err(PacingError::InvalidRefreshRate);
        }
        if max_fps == 0 {
            return Err(PacingError::InvalidFpsCap);
        }
        let target_fps = refresh_hz.min(f64::from(max_fps));
        let nanos = (1_000_000_000_f64 / target_fps).ceil();
        if !nanos.is_finite() || nanos > u64::MAX as f64 {
            return Err(PacingError::InvalidRefreshRate);
        }
        Ok(Self {
            refresh_hz,
            target_fps,
            minimum_interval: frame_interval(nanos),
            last_submit_at: None,
        })
    }
    /// Update the cap or refresh rate while keeping the last real submission.
    pub fn reconfigure(&mut self, refresh_hz: f64, max_fps: u32) -> Result<(), PacingError> {
        let mut replacement = Self::new(refresh_hz, max_fps)?;
        replacement.last_submit_at = self.last_submit_at;
        *self = replacement;
        Ok(())
    }

    /// Apply a validated cap without forgetting the most recent submission.
    pub fn set_max_fps(&mut self, max_fps: NonZeroU32) {
        self.target_fps = self.refresh_hz.min(f64::from(max_fps.get()));
        self.minimum_interval = frame_interval((1_000_000_000_f64 / self.target_fps).ceil());
    }

    pub fn target_fps(&self) -> f64 {
        self.target_fps
    }
    pub fn minimum_interval(&self) -> Duration {
        self.minimum_interval
    }
    pub fn next_deadline(&self) -> Option<Duration> {
        self.last_submit_at
            .map(|at| at.saturating_add(self.minimum_interval))
    }
    pub fn ready(&self, now: Duration) -> bool {
        self.next_deadline().is_none_or(|due| now >= due)
    }
    /// Call after submitting a frame. Missed slots are not compensated;
    /// no queued redraws or catch-up bursts are introduced.
    pub fn record_submit(&mut self, now: Duration) {
        self.last_submit_at = Some(now);
    }
}

// Round up to enforce the cap even with fractional refresh rates. A period
// cannot be shorter than one nanosecond.
fn frame_interval(rounded_nanos: f64) -> Duration {
    Duration::from_nanos((rounded_nanos as u64).max(1))
}

/// Evaluate interpolation progress from a monotonic elapsed duration, never a
/// rendered-frame count. The legacy transition easing is NOT defined here.
pub fn normalized_progress(elapsed: Duration, duration: Duration) -> f64 {
    if duration.is_zero() {
        return 1.0;
    }
    (elapsed.as_secs_f64() / duration.as_secs_f64()).clamp(0.0, 1.0)
}
