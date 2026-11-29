//! A caller-driven slideshow scheduler. All times use the same monotonic origin.
//! The owner supplies the timer, source and sampler and acts on returned outcomes.

use crate::{
    diagnostics::DiagnosticCode,
    platform::MonotonicClock,
    usage::{SAMPLE_BUDGET, UsageMetric, UsageSample, UtilizationSampler},
};
use std::time::Duration;

#[derive(Debug, Clone, Copy)]
pub struct LoadGuard {
    metric: UsageMetric,
    threshold_percent: f32,
}

impl LoadGuard {
    pub fn new(metric: UsageMetric, threshold_percent: f32) -> Option<Self> {
        (0.0..=100.0).contains(&threshold_percent).then_some(Self {
            metric,
            threshold_percent,
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SchedulerSettings {
    interval: Duration,
    guard: Option<LoadGuard>,
}

impl SchedulerSettings {
    /// Use validated YAML values. Pass `None` for a disabled guard.
    pub fn new(interval: Duration, guard: Option<LoadGuard>) -> Option<Self> {
        (!interval.is_zero()).then_some(Self { interval, guard })
    }
}

impl Default for SchedulerSettings {
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(30),
            guard: Some(LoadGuard {
                metric: UsageMetric::GpuTotal,
                threshold_percent: 60.0,
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageAvailability {
    Available,
    Empty,
}

pub trait ImageSource {
    type Image;

    /// Claim a usable image from the shared source, including any necessary
    /// decode. Return `None` when no image is available.
    fn claim(&mut self) -> Option<Self::Image>;

    /// Refresh the shared source once and report whether usable images exist.
    /// Discovery leaves any slideshow claim and presentation to the owner.
    fn rescan(&mut self) -> ImageAvailability;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    HighLoad,
    UnknownLoad,
}

impl SkipReason {
    /// The owner can record this once for the consumed deadline.
    pub fn diagnostic(self) -> Option<DiagnosticCode> {
        match self {
            Self::UnknownLoad => Some(DiagnosticCode::UnknownLoad),
            Self::HighLoad => None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum DeadlineOutcome<Image> {
    NoWork,
    Skipped(SkipReason),
    Transition(Image),
    NoImages,
    Rescanned(ImageAvailability),
}

#[derive(Debug)]
pub struct Scheduler {
    settings: SchedulerSettings,
    // None while startup, presentation or shell recovery is in progress.
    idle_source: Option<ImageAvailability>,
    paused: bool,
    next_due: Option<Duration>,
}

impl Scheduler {
    /// Start disarmed so opening composition can run without a load read.
    pub fn new(settings: SchedulerSettings) -> Self {
        Self {
            settings,
            idle_source: None,
            paused: false,
            next_due: None,
        }
    }

    /// Schedule the first full interval after composition completes, or start
    /// the empty-source retry when the owner discovers an empty source.
    pub fn enter_idle(&mut self, clock: &impl MonotonicClock, availability: ImageAvailability) {
        self.idle_source = Some(availability);
        self.arm_from(clock.elapsed());
    }

    /// Disarm until the owner finishes startup, presentation or recovery.
    pub fn suspend(&mut self) {
        self.idle_source = None;
        self.next_due = None;
    }

    /// Suppress future transitions without interrupting an active animation.
    pub fn pause(&mut self) {
        self.paused = true;
        self.next_due = None;
    }

    /// Resume an idle source after a full interval, without replaying missed ticks.
    pub fn resume(&mut self, clock: &impl MonotonicClock) {
        if self.paused {
            self.paused = false;
            self.arm_from(clock.elapsed());
        }
    }

    /// Absolute deadline in the injected clock's time domain.
    pub fn next_deadline(&self) -> Option<Duration> {
        self.next_due
    }

    /// Apply a validated reload after the owner updates source folders. Scan
    /// immediately, keeping a paused or active presentation disarmed.
    pub fn reload(
        &mut self,
        settings: SchedulerSettings,
        clock: &impl MonotonicClock,
        images: &mut impl ImageSource,
    ) -> ImageAvailability {
        let availability = images.rescan();
        self.settings = settings;
        if self.idle_source.is_some() {
            self.enter_idle(clock, availability);
        }
        availability
    }

    /// Consume at most one due opportunity. A transition hands its image to
    /// the owner and disarms until the owner calls `enter_idle` again.
    pub fn tick<S: ImageSource>(
        &mut self,
        clock: &impl MonotonicClock,
        sampler: &mut impl UtilizationSampler,
        images: &mut S,
    ) -> DeadlineOutcome<S::Image> {
        if self.idle_source == Some(ImageAvailability::Empty) {
            return self
                .retry_empty(clock, images)
                .map_or(DeadlineOutcome::NoWork, DeadlineOutcome::Rescanned);
        }
        let Some(due) = self.next_due else {
            return DeadlineOutcome::NoWork;
        };
        let started = clock.elapsed();
        if started < due {
            return DeadlineOutcome::NoWork;
        }
        if let Some(guard) = self.settings.guard {
            let sample = sampler.sample(guard.metric, SAMPLE_BUDGET);
            let decision_time = clock.elapsed();
            let within_budget = decision_time
                .checked_sub(started)
                .is_some_and(|elapsed| elapsed <= SAMPLE_BUDGET);
            let sample = match sample {
                UsageSample::Percent(percent) if within_budget => {
                    UsageSample::from_percent(percent)
                }
                _ => UsageSample::Unknown,
            };
            let reason = match sample {
                UsageSample::Percent(percent) if percent >= guard.threshold_percent => {
                    Some(SkipReason::HighLoad)
                }
                UsageSample::Unknown => Some(SkipReason::UnknownLoad),
                UsageSample::Percent(_) => None,
            };
            if let Some(reason) = reason {
                self.arm_from(decision_time);
                return DeadlineOutcome::Skipped(reason);
            }
        }

        if let Some(image) = images.claim() {
            self.suspend();
            DeadlineOutcome::Transition(image)
        } else {
            self.enter_idle(clock, ImageAvailability::Empty);
            DeadlineOutcome::NoImages
        }
    }

    pub(crate) fn retry_empty(
        &mut self,
        clock: &impl MonotonicClock,
        images: &mut impl ImageSource,
    ) -> Option<ImageAvailability> {
        if self.idle_source != Some(ImageAvailability::Empty) || clock.elapsed() < self.next_due? {
            return None;
        }
        let availability = images.rescan();
        self.enter_idle(clock, availability);
        Some(availability)
    }

    fn arm_from(&mut self, now: Duration) {
        self.next_due = if self.paused || self.idle_source.is_none() {
            None
        } else {
            now.checked_add(self.settings.interval)
        };
    }
}
